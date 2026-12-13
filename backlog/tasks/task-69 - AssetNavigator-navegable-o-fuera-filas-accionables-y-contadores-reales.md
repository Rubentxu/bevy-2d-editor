---
id: TASK-69
title: 'AssetNavigator navegable o fuera: filas accionables y contadores reales'
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:37Z'
updated_date: '2026-12-13T11:07:46Z'
labels:
  - ux
  - gui
dependencies: []
priority: medium
ordinal: 69000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Filas con aspecto de navegacion sin accion (AssetNavigator.tsx:53): clic en Files no lista nada y Tilesets/Primitives/Samples son count:0 literales (:85,93) haya o no datos. Engano inverso en menus: Schema Authoring y Project Asset Browser figuran disabled pero funcionan por otra ruta (menus.ts:292,316).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada fila del AssetNavigator abre su coleccion real o desaparece; ningun contador muestra 0 falso si hay datos
- [ ] #2 Schema Authoring y Project Asset Browser dejan de figurar disabled: enlazan a su ruta real (inspector/paleta)
- [ ] #3 Las filas interactivas son botones reales con nombre accesible y testid estable
<!-- AC:END -->
