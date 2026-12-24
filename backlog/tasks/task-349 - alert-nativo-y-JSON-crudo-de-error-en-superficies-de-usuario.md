---
id: TASK-349
title: alert() nativo y JSON crudo de error en superficies de usuario
status: In Progress
assignee: []
created_date: '2026-12-24T19:32:17Z'
updated_date: '2026-12-24T20:13:50Z'
labels:
  - ux
dependencies: []
priority: medium
ordinal: 349000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
InspectorPanel.tsx:975 usa alert() nativo para asset no encontrado frente al sistema de toasts del resto, y PlaygroundPanel vuelca error crudo en pre con detalle JSON truncado (PlaygroundPanel.tsx:430,435) y errores de bridge sin traducir (74,92). Hay que sustituir el alert por toast con acción cuando aplique, traducir los errores de Playground a lenguaje de usuario con el detalle técnico plegable para diagnóstico.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ninguna superficie de usuario usa alert() nativo
- [ ] #2 Los errores de Playground se leen como mensajes de usuario con detalle técnico colapsable, nunca JSON suelto como texto principal
<!-- AC:END -->
