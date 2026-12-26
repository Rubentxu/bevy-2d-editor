---
id: TASK-547
title: 'Barra de contexto en modo codigo: nombre del fichero y dirty reales'
status: Done
assignee: []
created_date: '2026-12-26T20:39:28Z'
updated_date: '2026-12-26T21:18:26Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 547000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shot 11): la barra dice 'No file open' y 'Saved' con fichero abierto y sin guardar. App ya recibe codeDirty+nombre; la barra recibe pendingNavigation?.fileId y su isDirty es false fuera de scene/asset. Falta conectar.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En modo codigo la barra nombra el fichero activo y marca unsaved cuando lo esta
- [x] #2 Al guardar, barra y pestana coinciden en 'Saved'
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 160d473. La barra recibia la intencion de navegacion (null) y nunca el dirty real, por eso decia 'No file open'+'Saved' con fichero sin guardar. Ahora consume la misma pareja codeDirty/codeFileName que el editor (identidad TASK-518), sin segunda fuente; spec focal 3 passed segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
