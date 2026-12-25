---
id: TASK-444
title: Navegación de escenas y protección dirty accesible
status: In Progress
assignee: []
created_date: '2026-12-25T22:02:34Z'
updated_date: '2026-12-25T22:47:45Z'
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
- [ ] #1 Crear dos escenas permite navegar mediante UI y muestra dirty por escena.
- [ ] #2 Cambio y borrado con cambios pendientes ejercitan guard real; cancelar conserva documento y cambios.
- [ ] #3 Caso de escena única tiene política de borrado explícita y verificable; preservar guard de código y pruebas existentes.
<!-- AC:END -->
