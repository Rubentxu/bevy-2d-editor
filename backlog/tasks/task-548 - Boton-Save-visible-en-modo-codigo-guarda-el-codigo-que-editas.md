---
id: TASK-548
title: Boton Save visible en modo codigo guarda el codigo que editas
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:36Z'
updated_date: '2026-12-26T21:18:27Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 548000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shot 12): con main.rs dirty, el Save del menubar abre modal de escena y el codigo sigue sin guardar, sin toast. Ctrl+S y Save-and-Leave funcionan; falta rutear la superficie visible o anunciar el atajo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Save con foco en modo codigo guarda el fichero activo (o no se ofrece con causa visible)
- [ ] #2 Tras guardar, el dirty del editor y la barra se limpian a la vez
<!-- AC:END -->
