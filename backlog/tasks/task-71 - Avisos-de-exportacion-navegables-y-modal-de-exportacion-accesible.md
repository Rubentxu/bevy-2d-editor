---
id: TASK-71
title: Avisos de exportacion navegables y modal de exportacion accesible
status: Done
assignee: []
created_date: '2026-12-13T08:02:43Z'
updated_date: '2026-12-25T09:19:12Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 71000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
ExportRustModal es un div sin role=dialog ni Close con testid (ExportRustModal.tsx:46) pese a seguir el patron de ImportDialog/SaveSceneModal; los avisos traen entity_stable_id (code-export.ts:7) que el modal no usa: el aviso no lleva a la entidad a corregir. Copy sin confirmacion (ver tambien tarea de errores visibles).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El modal de exportacion es un dialogo accesible (rol, nombre, Escape y Close con testid) como los demas modales
- [x] #2 Cada aviso con entidad permite navegar a ella (seleccion/foco en jerarquia e inspector) y cerrar el modal
- [x] #3 El contador de avisos se anticipa antes de descargar (en el propio modal ya existe; mantener visible antes de Download)
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-71)**: patron copiado de SaveSceneModal (useDialogKeyboard: Escape a nivel documento + trampa Tab, backdrop cierra, role=dialog + aria-modal + aria-labelledby con foco inicial, Close export-rs-close-btn tambien en rama de error). Navegacion de avisos por el canal tipado existente setSelectedEntityId del workspace controller (el mismo que usa el Validation Center), cableado App -> AppShell -> modal con prop opcional; sin bus nuevo ni puentes window. Avisos sin entity_stable_id quedan texto plano. Contador conservado visible antes de Download.
- **Evidencia**: spec task71 verde por UI real (rol+nombre accesible, contador antes de Download por orden DOM, clic en aviso cierra y selecciona la entidad en jerarquia e inspector, reapertura con Escape y Close); regresiones TASK-76 y copiar-de-TASK-70 verdes; tsc/eslint/prettier limpios. CI 13/13 en PR #273.
- **Residuales**: devolucion de foco al cerrar, render visual responsivo y Escape en ImportDialog son TASK-72 (el patron copiado no devuelve foco y no se toco a proposito).
- **Merge**: PR #273 squash (`7284c33`) en `origin/main`.
