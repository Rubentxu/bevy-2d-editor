---
id: TASK-542
title: >-
  Primer arranque: Load sin proyecto guardado ofrece siguiente accion, no error
  crudo
status: In Progress
assignee: []
created_date: '2026-12-26T20:38:45Z'
updated_date: '2026-12-26T21:37:10Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 542000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shot 67): Load en primer arranque da toast 'project.json not found' sin salida. Esperado: 'No hay proyecto guardado aun' con acciones (guardar primero / abrir ejemplo).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Load sin proyecto muestra estado vacio comprensible con accion siguiente ejecutable
- [ ] #2 Con proyecto guardado, Load conserva el comportamiento actual (regresion)
<!-- AC:END -->
