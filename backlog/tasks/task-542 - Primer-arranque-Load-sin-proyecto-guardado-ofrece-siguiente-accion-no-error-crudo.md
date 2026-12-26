---
id: TASK-542
title: >-
  Primer arranque: Load sin proyecto guardado ofrece siguiente accion, no error
  crudo
status: Done
assignee: []
created_date: '2026-12-26T20:38:45Z'
updated_date: '2026-12-26T21:50:28Z'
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
- [x] #1 Load sin proyecto muestra estado vacio comprensible con accion siguiente ejecutable
- [x] #2 Con proyecto guardado, Load conserva el comportamiento actual (regresion)
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre c67c709. Rust ya distinguia 'project.json not found' de corrupcion; la UI lo pintaba como fallo crudo. Ahora ausencia = estado comprensible con acciones (guardar primero / abrir ejemplo via guardia de TASK-538) y corrupcion sigue siendo error con causa. Spec primer-arranque y post-guardado segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
