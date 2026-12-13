---
id: TASK-71
title: Avisos de exportacion navegables y modal de exportacion accesible
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:43Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 71000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
ExportRustModal es un div sin role=dialog ni Close con testid (ExportRustModal.tsx:46) pese a seguir el patron de ImportDialog/SaveSceneModal; los avisos traen entity_stable_id (code-export.ts:7) que el modal no usa: el aviso no lleva a la entidad a corregir. Copy sin confirmacion (ver tambien tarea de errores visibles).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El modal de exportacion es un dialogo accesible (rol, nombre, Escape y Close con testid) como los demas modales
- [ ] #2 Cada aviso con entidad permite navegar a ella (seleccion/foco en jerarquia e inspector) y cerrar el modal
- [ ] #3 El contador de avisos se anticipa antes de descargar (en el propio modal ya existe; mantener visible antes de Download)
<!-- AC:END -->
