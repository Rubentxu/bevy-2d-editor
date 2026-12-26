---
id: TASK-550
title: 'Feedback de acciones: toasts sin duplicar y confirmacion de guardado de codigo'
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:54Z'
updated_date: '2026-12-26T21:37:10Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 550000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shots 21): dos Undo fallidos seguidos duplican toast identico (addToast no deduplica; el patron de colapso de MenuBar no se reutiliza); Ctrl+S/Save-and-Leave/Discard no confirman nada (silencio ambiguo).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Toasts iguales repetidos en ventana corta colapsan en uno
- [ ] #2 Guardar/descartar codigo confirma brevemente ('Guardado') sin tapar el trabajo
<!-- AC:END -->
