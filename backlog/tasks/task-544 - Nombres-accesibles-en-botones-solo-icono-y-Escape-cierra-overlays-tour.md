---
id: TASK-544
title: Nombres accesibles en botones solo-icono y Escape cierra overlays (tour)
status: Done
assignee: []
created_date: '2026-12-26T20:39:02Z'
updated_date: '2026-12-26T22:03:13Z'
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
- [x] #1 Todo boton solo-icono reutilizable tiene nombre accesible propio (sin depender de title)
- [x] #2 Escape cierra tour y overlays top-level devolviendo el foco a un sitio sensato
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 831c0fe. Inventario: 14 botones solo-glifo sin nombre en 9 ficheros (refresh, jump-to-source, remove-component por instancia, crear escena, validador, tileset, code editor...). Ahora todos con aria-label que distingue la instancia; auditoria DOM en superficies recorridas devuelve []. Escape cierra tour y welcome via useDialogKeyboard restaurando foco. Nombres en superficies no montadas verificados por codigo: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
