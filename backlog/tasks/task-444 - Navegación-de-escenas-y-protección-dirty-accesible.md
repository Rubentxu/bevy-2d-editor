---
id: TASK-444
title: Navegación de escenas y protección dirty accesible
status: Done
assignee: []
created_date: '2026-12-25T22:02:34Z'
updated_date: '2026-12-25T23:04:57Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:scene-navigation
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: high
type: task
ordinal: 444000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-006/E-011: comprobar montaje de pestañas y rutas de borrado; E-005 es flujo ya aclarado, no bug nuevo.
Reserva: scene-navigation
Referencias: SceneTabs.tsx, useSceneHandlers.ts, AppShell.tsx
Antecedentes: TASK-28, TASK-138
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear dos escenas permite navegar mediante UI y muestra dirty por escena.
- [x] #2 Cambio y borrado con cambios pendientes ejercitan guard real; cancelar conserva documento y cambios.
- [x] #3 Caso de escena única tiene política de borrado explícita y verificable; preservar guard de código y pruebas existentes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre b39945f (worker: spec nuevo 1 passed con sesion real completa, regresiones multi-scene/task138/task26 7 passed y task28 14 passed). Navegacion por UI con dirty por escena verificado; guards reales de cambio/borrado ejercitados con Cancelar conservando; gap real corregido: pestanas eran div sin foco (ahora tablist accesible con dirty en el nombre). Politica escena unica explicita: Delete deshabilitado con motivo visible + LAST_SCENE backend intacto. Flechas entre pestanas y lector de pantalla real NOT_RUN declarados.
<!-- SECTION:FINAL_SUMMARY:END -->
