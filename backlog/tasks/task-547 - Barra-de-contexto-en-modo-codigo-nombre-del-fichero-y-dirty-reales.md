---
id: TASK-547
title: 'Barra de contexto en modo codigo: nombre del fichero y dirty reales'
status: In Progress
assignee: []
created_date: '2026-12-26T20:39:28Z'
updated_date: '2026-12-26T21:07:39Z'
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
- [ ] #1 En modo codigo la barra nombra el fichero activo y marca unsaved cuando lo esta
- [ ] #2 Al guardar, barra y pestana coinciden en 'Saved'
<!-- AC:END -->
