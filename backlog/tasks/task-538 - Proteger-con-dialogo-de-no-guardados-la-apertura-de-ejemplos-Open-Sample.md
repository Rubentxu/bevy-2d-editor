---
id: TASK-538
title: Proteger con dialogo de no-guardados la apertura de ejemplos (Open Sample)
status: Done
assignee: []
created_date: '2026-12-26T20:38:11Z'
updated_date: '2026-12-26T21:18:23Z'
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
- [x] #1 Con documento dirty, Open Sample muestra Guardar/Descartar/Cancelar antes de montar el ejemplo
- [x] #2 Cancelar conserva documento y dirty intactos; Guardar persiste y luego abre el ejemplo
- [x] #3 Spec focal del recorrido con dirty y sin dirty
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 3324194. Open Sample descartaba trabajo dirty sin dialogo; ahora reutiliza la misma guardia de resolucion unica (Save persiste y abre, Discard abre, Cancel conserva documento/dirty/foco). Spec focal por camino segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
