---
id: TASK-538
title: Proteger con dialogo de no-guardados la apertura de ejemplos (Open Sample)
status: In Progress
assignee: []
created_date: '2026-12-26T20:38:11Z'
updated_date: '2026-12-26T21:07:38Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 538000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shots 51-52): abrir Demo-Plataformas con cambios sin guardar descarta el trabajo sin ningun dialogo. UnsavedChangesDialog existe y se usa al cambiar de pestana; handleOpenSample no pasa por esa guardia. Solo cablear la ruta.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con documento dirty, Open Sample muestra Guardar/Descartar/Cancelar antes de montar el ejemplo
- [ ] #2 Cancelar conserva documento y dirty intactos; Guardar persiste y luego abre el ejemplo
- [ ] #3 Spec focal del recorrido con dirty y sin dirty
<!-- AC:END -->
