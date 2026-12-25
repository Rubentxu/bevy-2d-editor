---
id: TASK-379
title: La primera entidad nace con un warning permanente en Problems
status: Done
assignee: []
created_date: '2026-12-24T22:16:16Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 379000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-auditoria UX final: Add Entity crea la entidad visible (TASK-358) pero su Sprite2D nace sin asset y la validacion marca editor.Sprite2D has empty asset path desde el primer clic: Problems nunca esta limpio en el camino feliz recien creado, y el badge vive siempre encendido ensenando ruido. Hay que reconciliar la plantilla con la validacion: o la plantilla nace con un asset placeholder real del proyecto, o la regla de validacion no advierte el estado plantilla sin asset (declarandolo en su mensaje), conservando el aviso cuando el usuario borra/vacia el asset de una entidad existente. La decision debe quedar en el propio mensaje/regla, no en silenciar Problems.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear la primera entidad no deja ningun warning en Problems
- [x] #2 Vaciar el asset de una entidad existente sigue avisando en Problems
<!-- AC:END -->
