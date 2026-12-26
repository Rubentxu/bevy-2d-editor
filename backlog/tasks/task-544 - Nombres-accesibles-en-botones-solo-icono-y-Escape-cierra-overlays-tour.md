---
id: TASK-544
title: Nombres accesibles en botones solo-icono y Escape cierra overlays (tour)
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:02Z'
updated_date: '2026-12-26T21:50:32Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 544000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shots 69/53): botones glyph-only sin aria-label (refresh, open, x2 remove, + escena); Escape no cierra el tour y este tapa Properties/Inspector.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Todo boton solo-icono reutilizable tiene nombre accesible propio (sin depender de title)
- [ ] #2 Escape cierra tour y overlays top-level devolviendo el foco a un sitio sensato
<!-- AC:END -->
